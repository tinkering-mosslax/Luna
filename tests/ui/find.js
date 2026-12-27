// Find uses only the open chat's message data, not the DOM tail or the host search.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const fixture = path.join(ui, '__find.html');

(async () => {
  const browser = await chromium.launch();
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    const setup = `
      window.__LUNA_MODE='chat';window.__LUNA_ANCHOR={side:'above',tail:210,room:720};
      const sel = { project:'F:/P', worktree:'F:/P', agent:'pi', conversation:'here' };
      const items = Array.from({length:420}, (_, i) => ({id:i+1, role:i%2?'assistant':'user', text:'Fixture message '+i}));
      items[0].text = 'Old note with [Map] and another [MAP].';
      items[220] = {id:221, role:'tool', text:'[Map] in a tool row'};
      items[419].text = 'Most recent note with [map].';
      window.__MOCK = {handle(c) {
        if (c==='get_agents') return [{id:'pi', name:'Pi', available:true}];
        if (c==='get_projects') return {projects:[{path:'F:/P', name:'P'}]};
        if (c==='get_worktrees') return [{path:'F:/P', name:'P'}];
        if (c==='get_snapshot' || c==='select') return {chat:1, selection:sel, items, chats:[]};
      }};
      window.otherConversation = () => window.__emit('chat', {kind:'reset', chat:1, snapshot:{
        selection:{...sel, conversation:'other'}, items:[{id:701, role:'user', text:'Different conversation'}], chats:[]
      }});
      ${mock}`;
    fs.writeFileSync(fixture, fs.readFileSync(path.join(ui, 'chat.html'), 'utf8')
      .replace('<script src="chat.js"></script>', () => `<script>${setup}</script><script src="chat.js"></script>`));
    for (const colorScheme of ['light', 'dark']) {
      const p = await browser.newPage({ colorScheme, reducedMotion: colorScheme === 'dark' ? 'reduce' : 'no-preference', viewport: { width: 500, height: 760 } });
      p.setDefaultTimeout(7000);
      const errors = [];
      p.on('pageerror', e => errors.push(e.message));
      await p.goto(pathToFileURL(fixture).href);
      const transcript = p.locator('#messages');
      const composer = p.locator('#input');
      const query = p.locator('#chat-find-query');
      const pane = p.locator('#chat-find');
      const status = p.locator('#chat-find-status');
      const expectStatus = (text) => status.getByText(text, { exact: true }).waitFor();
      const highlight = () => p.evaluate(() => {
        const h = CSS.highlights.get('luna-find');
        const range = h && [...h][0];
        const row = range?.startContainer.parentElement.closest('[data-id]');
        return range && { text: range.toString(), id: row?.dataset.id, inHistory: !!row?.closest('#chat-find-history') };
      });
      await transcript.getByText('Most recent note with [map].', { exact: true }).waitFor();
      assert.equal(await transcript.locator('[data-id="1"]').count(), 0);
      const geometry = () => transcript.evaluate(el => [el.scrollTop, el.querySelectorAll('[data-id]').length]);
      await composer.fill('Keep this unsent');
      await p.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const initial = await geometry();
      await p.keyboard.press('Control+f');
      assert.equal(await p.evaluate(() => document.activeElement.id), 'chat-find-query');
      // compact bar floating at the top right; the transcript keeps its size and place
      const bar = await p.evaluate(() => {
        const f = document.getElementById('chat-find').getBoundingClientRect();
        const w = document.querySelector('.messages-wrap').getBoundingClientRect();
        const m = document.getElementById('messages').getBoundingClientRect();
        return { right: w.right - f.right, top: f.top - w.top, narrower: f.width <= 240 && f.height <= 30,
          sameBox: Math.abs(m.top - w.top) < 1 && Math.abs(m.bottom - w.bottom) < 1 };
      });
      assert(bar.right < 16 && bar.top < 6 && bar.narrower && bar.sameBox, JSON.stringify(bar));
      assert.equal((await geometry())[0], initial[0], 'opening Find moves nothing');
      await query.fill('[map]');
      await expectStatus('1 of 3');
      assert.deepEqual(await highlight(), { text: '[Map]', id: '1', inHistory: true });
      assert.equal(await p.locator('#chat-find-history [data-id="1"].msg.user').count(), 1, 'shown as a real chat bubble');
      assert.equal((await geometry())[1], initial[1], 'live transcript mounts no old rows');
      // Clearing the query stays at the last match (like a browser's Find), unhighlighted.
      const slice = p.locator('#chat-find-history');
      const sliceTop = await slice.evaluate(el => el.scrollTop);
      await query.fill('');
      await p.waitForTimeout(80);
      assert(await slice.isVisible(), 'clearing keeps the last match on screen');
      assert.equal(await slice.evaluate(el => el.scrollTop), sliceTop);
      assert.equal(await p.evaluate(() => CSS.highlights.has('luna-find')), false);
      await query.fill('[map]');
      await expectStatus('1 of 3');
      await query.press('Enter');
      await expectStatus('2 of 3');
      assert.equal((await highlight()).text, '[MAP]');
      await p.keyboard.press('F3');
      await expectStatus('3 of 3');
      assert.deepEqual(await highlight(), { text: '[map]', id: '420', inHistory: false });
      assert(await p.locator('#chat-find-history').isHidden());
      await query.press('Enter');
      await expectStatus('1 of 3');
      await query.press('Shift+Enter');
      await expectStatus('3 of 3');
      await p.evaluate(() => window.__emit('chat', { kind:'item', chat:1,
        item:{ id:420, role:'assistant', text:'Most recent note with [map] and another [map].' } }));
      await expectStatus('3 of 4');
      await query.fill('no such words');
      await expectStatus('No matches');
      assert(await pane.getByRole('button', { name: 'Next match' }).isDisabled());
      await query.press('Escape');
      await pane.waitFor({ state: 'hidden' });
      assert.equal(await composer.inputValue(), 'Keep this unsent');
      assert.equal(await p.evaluate(() => document.activeElement.id), 'input');
      // No matches for the last query: Esc stays at the last match found (420), mounts nothing.
      const back = await transcript.evaluate(el => {
        const r = el.querySelector('[data-id="420"]').getBoundingClientRect(), b = el.getBoundingClientRect();
        // (its matched first line is on screen; the reply grew below it while Find was open)
        return { visible: r.top >= b.top - 1 && r.top + 20 <= b.bottom, rows: el.querySelectorAll('[data-id]').length };
      });
      assert(back.visible && back.rows === initial[1], JSON.stringify(back));
      assert.equal(await p.evaluate(() => CSS.highlights.has('luna-find')), false);
      // Esc also stays where the last match was.
      await p.keyboard.press('Control+f');
      await query.fill('Fixture message 341');
      await expectStatus('1 of 1');
      assert.equal((await highlight()).inHistory, false);
      await query.press('Escape');
      await pane.waitFor({ state: 'hidden' });
      const inView = (id) => transcript.evaluate((el, id) => {
        const r = el.querySelector(`[data-id="${id}"]`)?.getBoundingClientRect(), b = el.getBoundingClientRect();
        return !!r && r.top >= b.top - 1 && r.bottom <= b.bottom + 1;
      }, id);
      await p.waitForTimeout(500); // (a short smooth scroll or fade to the match finishes)
      assert(await inView('342'), 'Esc leaves the last match on screen');
      // An older match from the temporary slice is carried into the transcript, same height.
      await p.keyboard.press('Control+f');
      await query.fill('[map]');
      await expectStatus('1 of 4');
      const sliceAt = await slice.evaluate(el => {
        const r = el.querySelector('[data-id="1"]').getBoundingClientRect();
        return r.top - el.getBoundingClientRect().top;
      });
      await query.press('Escape');
      await pane.waitFor({ state: 'hidden' });
      const liveAt = await transcript.evaluate(el => {
        const r = el.querySelector('[data-id="1"]')?.getBoundingClientRect();
        return r && { at: r.top - el.getBoundingClientRect().top, top: el.scrollTop };
      });
      // (the very first message can only go as low as the top of the transcript)
      assert(liveAt && (Math.abs(liveAt.at - sliceAt) <= 2 || (liveAt.top === 0 && liveAt.at < sliceAt)),
        JSON.stringify({ sliceAt, liveAt }));
      await p.locator('#jump-latest').waitFor({ state: 'visible', timeout: 1000 }); // not following: offered
      // Only the rows around that match are mounted (Esc stays cheap in a long chat).
      const mounted = () => transcript.evaluate(el => el.querySelectorAll('[data-id]').length);
      assert((await mounted()) <= 41, `mounted ${await mounted()}`);
      await p.evaluate(() => window.__emit('chat', { kind:'item', chat:1, item:{ id:900, role:'assistant', text:'Arrived while reading' } }));
      assert.equal(await transcript.locator('[data-id="900"]').count(), 0, 'a new reply does not land in the old part');
      // Reading down loads later rows; Jump to latest puts the tail back.
      await transcript.hover();
      for (let i = 0; i < 15 && !(await transcript.locator('[data-id="60"]').count()); i++) {
        await p.mouse.wheel(0, 800);
        await p.waitForTimeout(80);
      }
      assert.equal(await transcript.locator('[data-id="60"]').count(), 1, 'scrolling down reads on');
      await p.locator('#jump-latest').click();
      await transcript.locator('[data-id="900"]').waitFor();
      assert.equal(await mounted(), 80);
      await p.waitForFunction(() => { const m = document.getElementById('messages'); return m.scrollHeight - m.clientHeight - m.scrollTop <= 4; });
      // A reset/new transcript must clear a pending query and must not reveal the old chat.
      await p.keyboard.press('Control+f');
      await query.fill('[map]');
      await p.evaluate(() => window.otherConversation());
      await pane.waitFor({ state:'hidden' });
      await transcript.getByText('Different conversation', {exact:true}).waitFor();
      await p.keyboard.press('Control+f');
      assert.equal(await query.inputValue(), '');
      await query.fill('[map]');
      await expectStatus('No matches');
      await query.press('Escape');
      assert.equal(await p.evaluate(() => window.__calls.filter(([cmd]) => ['search_conversations', 'send_message'].includes(cmd)).length), 0);
      assert.deepEqual(errors, []);
      await p.close();
      console.log(`PASS ${colorScheme}: full local history, exact passage, navigation, live edits, Escape/draft and chat isolation`);
    }
    console.log('ALL PASS');
  } finally {
    fs.rmSync(fixture, { force: true });
    await browser.close();
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
