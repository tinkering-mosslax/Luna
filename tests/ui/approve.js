// The approval and transcript are different windows. Mock their host commands, not their UI.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const html = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
const setup = `
  const flags = new URL(location.href).searchParams;
  const approval = flags.has('approval');
  const selection = { project: 'F:/Tinkering/Mosslax', worktree: 'F:/Tinkering/Mosslax', agent: 'pi', conversation: '1' };
  const transcript = chat => ({ chat, selection, busy: false, items: [{ id: chat, role: 'assistant', text: 'Transcript ' + chat }] });
  const cards = [
    { id: 20, role: 'permission', text: 'echo hello', meta: { tool: 'Bash', requestId: 'p', status: 'pending', canAlways: true } },
    { id: 21, role: 'question', text: 'Proceed?', meta: { questionId: 'q', status: 'pending', fields: [{ key: 'answer', kind: 'yesno' }] } },
  ];
  if (flags.has('handoff')) window.__LUNA_PREWARM = true;
  window.__LUNA_ANCHOR = { side: 'below', tail: 340, room: 700 };
  const firstReview = { id: 1, width: flags.has('wide') ? 640 : 340, snapshot: { chat: 2, agent: 'Claude', items: cards.slice() } };
  if (approval && flags.has('warm')) {
    window.__LUNA_APPROVAL_WARM = true;
    window.__firstReview = firstReview;
  } else if (approval) window.__LUNA_APPROVAL_START = firstReview;
  window.__MOCK = { handle(cmd, args) {
    if (cmd === 'get_snapshot') return flags.has('current') ? { ...transcript(2), items: cards } : transcript(1);
    if (cmd === 'show_chat') {
      if (flags.has('handoff')) return { ...transcript(args.chat),
        selection: { ...selection, worktree: 'F:/Tinkering/Mosslax/topic' }, items: cards };
      return transcript(args.chat);
    }
    if (cmd === 'get_worktrees' && window.__holdPicker) {
      return new Promise(resolve => { window.__releasePicker = () => resolve([
        { path: 'F:/Tinkering/Mosslax/topic', name: 'topic' },
      ]); });
    }
    if (cmd === 'approval_hide') window.__hidden = args.id;
    if (cmd === 'approval_snapshot') return { chat: 2, agent: 'Claude', items: cards };
    if (cmd === 'approval_layout') {
      const below = flags.has('below');
      const a = { side: below ? 'below' : 'above', tail: 170, left: 8, top: below ? 12 : 8,
        height: flags.has('short') ? 128 : args.height };
      if (flags.has('delay')) return new Promise(resolve => { window.__place = () => resolve(a); });
      return a;
    }
    if (cmd === 'answer_permission' || cmd === 'answer_question') {
      const id = cmd === 'answer_permission' ? 'p' : 'q';
      cards.splice(cards.findIndex(c => (c.meta.requestId || c.meta.questionId) === id), 1);
      window.__emit('approval-changed');
    }
  } };
`;

(async () => {
  const browser = await chromium.launch();
  try {
    const ctx = await browser.newContext({ viewport: { width: 680, height: 900 }, reducedMotion: 'reduce' });
    await ctx.route('https://luna.test/**', r => {
      const url = new URL(r.request().url());
      if (url.pathname !== '/chat.html') return r.fulfill({ path: path.join(ui, url.pathname.slice(1)) });
      return r.fulfill({ contentType: 'text/html', body: html.replace('<script src="chat.js"></script>',
        `<script>${setup}\n${mock}</script><script src="chat.js"></script>`) });
    });
    const url = 'https://luna.test/chat.html';
    const chat = await ctx.newPage(), approval = await ctx.newPage();
    await approval.setViewportSize({ width: 356, height: 508 });
    const main = id => chat.locator('#bubble.live #messages').getByText('Transcript ' + id, { exact: true }).waitFor();
    const calls = (page, name) => page.evaluate(n => window.__calls.filter(([cmd]) => cmd === n).map(([, args]) => args), name);
    const open = async (query = '') => {
      await approval.goto(url + '?approval' + query);
      await approval.locator('#bubble.live #approve-body').getByText('Proceed?', { exact: true }).waitFor();
    };
    await chat.goto(url);
    await main(1);
    await chat.evaluate(() => {
      window.__emit('approval-active', true);
      document.hasFocus = () => false;
      window.dispatchEvent(new Event('blur'));
    });
    await approval.goto(url + '?approval&below&delay');
    await approval.waitForFunction(() => !!window.__place);
    assert.equal(await approval.locator('#bubble.live').count(), 0);
    await approval.evaluate(() => window.__place());
    await approval.locator('#bubble.live').waitFor();
    await approval.getByRole('heading', { name: 'Review request', exact: true }).waitFor();
    assert.equal(await approval.locator('#approve .sheet-head button').count(), 0);
    assert.equal(await approval.locator('#stage').getAttribute('data-side'), 'below');
    assert.equal(await chat.locator('#stage').getAttribute('data-side'), 'below'); // the underlying chat never moved
    await main(1);
    assert.equal((await calls(approval, 'approval_show')).length, 1);
    assert.deepEqual(await calls(approval, 'get_snapshot'), []);
    assert.deepEqual(await calls(approval, 'mark_read'), []);
    console.log('PASS approval waits for placement, then opens on the final side without touching the chat');

    // Compare the real computed CSS for both kinds of bubble in their entrance
    // state, rather than racing to sample a partially completed animation.
    const entrance = async (page, contents) => {
      await page.emulateMedia({ reducedMotion: 'no-preference' });
      const styles = await page.evaluate(selector => {
        const bubble = document.querySelector('#bubble');
        bubble.classList.add('pop');
        const animations = [bubble, bubble.querySelector('.glass'), bubble.querySelector(selector)].map(el => {
          const css = getComputedStyle(el);
          return [css.animationName, css.animationDuration, css.animationDelay, css.animationTimingFunction];
        });
        bubble.classList.remove('pop');
        return animations;
      }, contents);
      await page.emulateMedia({ reducedMotion: 'reduce' });
      return styles;
    };
    const normalEntrance = await entrance(chat, '.content');
    assert.equal(normalEntrance[0][0], 'bubble-in');
    assert.equal(normalEntrance[1][0], 'glass-in, fade-in');
    assert.equal(normalEntrance[2][0], 'contents-in');
    assert.deepEqual(await entrance(approval, '#approve'), normalEntrance);
    console.log('PASS review glass, bubble and text use the ordinary entrance timing');

    await approval.locator('#approve-body').getByText('Claude wants to use Bash', { exact: true }).waitFor();
    const families = await approval.evaluate(() =>
      [...document.querySelectorAll('#approve h2, #approve .perm-title, #approve .perm-detail, #approve .btn')]
        .map(e => getComputedStyle(e).fontFamily));
    assert.equal(new Set(families).size, 1);
    assert.match(families[0], /Manrope/);
    console.log('PASS the review heading, command detail and choices use the same typeface');
    await approval.getByRole('button', { name: 'Always allow this', exact: true }).waitFor();
    await approval.getByRole('button', { name: 'Allow', exact: true }).click();
    assert.deepEqual(await calls(approval, 'answer_permission'), [{ chat: 2, requestId: 'p', decision: 'allow' }]);
    await approval.getByRole('button', { name: 'Yes', exact: true }).click();
    assert.deepEqual(await calls(approval, 'answer_question'), [{ chat: 2, id: 'q', answer: { answer: true } }]);
    await chat.evaluate(() => window.__emit('bubble-show', { mode: 'reply:3', showing: 30 }));
    await main(3);
    await approval.waitForFunction(() => window.__hidden === 1);
    await main(3);
    assert.deepEqual((await calls(chat, 'show_chat')).map(a => a.chat), [3]);
    assert.deepEqual(await calls(chat, 'tuck_away'), []);
    console.log('PASS answers target the requester; approval auto-close cannot close the transcript or a Reply');

    await approval.setViewportSize({ width: 656, height: 508 });
    await open('&wide');
    assert.equal((await calls(approval, 'approval_layout'))[0].width, 640);
    assert.equal(Math.round((await approval.locator('#bubble').boundingBox()).width), 640);
    assert.ok(await approval.locator('.perm:not(.question) > .perm-actions').evaluate(row =>
      Math.abs(row.getBoundingClientRect().right - row.lastElementChild.getBoundingClientRect().right) <= 1));
    assert.deepEqual(await approval.locator('.perm:not(.question) > .perm-actions button').allTextContents(), ['Allow', 'Always allow this', 'Deny']);
    console.log('PASS wide review uses the requested width and right-aligns the unchanged approval choices');
    await approval.setViewportSize({ width: 356, height: 508 });

    await open('&short');
    // The native window can resize after layout arrives. An absolute, panel-local
    // tail remains centred; the header is fully inside the new window.
    await approval.setViewportSize({ width: 356, height: 148 });
    await approval.waitForFunction(() => {
      const r = document.querySelector('#bubble').getBoundingClientRect();
      return r.top === 8 && r.left === 8 && r.height === 128;
    });
    const rects = await approval.evaluate(() => {
      const bounds = (q) => document.querySelector(q).getBoundingClientRect().toJSON();
      return { panel: bounds('#bubble'), header: bounds('#approve .sheet-head'),
        tail: bounds('#tail'), body: document.querySelector('#approve-body').scrollHeight,
        bodyBox: bounds('#approve-body') };
    });
    assert.equal(rects.panel.top, 8, JSON.stringify({ rects, layout: await calls(approval, 'approval_layout'), style: await approval.locator('#bubble').getAttribute('style') }));
    assert.ok(rects.header.top >= rects.panel.top && rects.header.bottom <= rects.panel.bottom);
    assert.equal(rects.tail.x + rects.tail.width / 2, 178);
    assert.ok(rects.body > rects.bodyBox.height);
    console.log('PASS the compact approval has a full header, a centred tail and scrollable cards after native resize');
    await approval.setViewportSize({ width: 356, height: 508 });
    await approval.keyboard.press('Escape');
    await approval.waitForFunction(() => window.__hidden === 1);
    await main(3);
    assert.deepEqual(await calls(approval, 'answer_question'), []);
    await approval.goto(url + '?approval&warm');
    await approval.waitForFunction(() => window.__calls?.some(([cmd]) => cmd === 'approval_ready'));
    assert.deepEqual((await approval.evaluate(() => window.__calls)).map(([cmd]) => cmd), ['approval_ready']);
    assert.equal(await approval.locator('#bubble.live').count(), 0);
    await approval.evaluate(() => window.__emit('approval-reopen', window.__firstReview));
    await approval.locator('#bubble.live #approve-body').getByText('Proceed?', { exact: true }).waitFor();
    assert.deepEqual(await calls(approval, 'approval_snapshot'), []);
    assert.equal((await calls(approval, 'approval_show')).length, 1);
    await approval.getByRole('button', { name: 'Allow', exact: true }).click();
    await approval.locator('#approve-body .perm').first().getByText('Proceed?', { exact: true }).waitFor();
    assert.ok((await calls(approval, 'approval_snapshot')).length >= 1);
    console.log('PASS startup review stays hidden and empty until ready and requested; later updates still refresh');
    await approval.keyboard.press('Escape');
    await approval.waitForFunction(() => window.__hidden === 1);
    await main(3);
    await approval.evaluate(() => window.__emit('approval-reopen', {
      ...window.__firstReview, id: 2,
      snapshot: { ...window.__firstReview.snapshot, chat: 4 },
    }));
    await approval.locator('#bubble.live #approve-body').getByText('Proceed?', { exact: true }).waitFor();
    await approval.evaluate(() => window.__emit('approval-close', 1)); // stale notification
    assert.deepEqual(await calls(approval, 'show_chat'), []);
    assert.deepEqual(await calls(approval, 'approval_hide'), [{ id: 1 }]);
    // A warmed but tucked chat opens straight to the target even while its picker
    // is waiting for Git metadata. Capture actual CSS animations, not a wall-clock race.
    const handoff = await ctx.newPage();
    await handoff.emulateMedia({ reducedMotion: 'no-preference' });
    await handoff.goto(url + '?handoff');
    await handoff.waitForFunction(() => window.__emitted?.some(([event]) => event === 'bubble-ready')
      && window.__calls?.some(([cmd]) => cmd === 'list_conversations'));
    await handoff.evaluate(() => {
      window.__holdPicker = true;
      const bubble = document.querySelector('#bubble');
      window.__handoffMotion = {};
      bubble.addEventListener('animationstart', (event) => {
        if (event.target === bubble && event.animationName === 'bubble-in') {
          window.__handoffMotion.shell = bubble.getAnimations().find(a => a.animationName === 'bubble-in').effect.getTiming().duration;
        }
        if (event.target.matches('.content')) window.__handoffMotion.text = event.animationName;
      });
      window.__emit('approval-active', true);
      window.__emit('bubble-show', { mode: 'working:4', showing: 40 });
    });
    await handoff.waitForFunction(() => !!window.__releasePicker
      && window.__calls.some(([cmd, args]) => cmd === 'mark_read' && args.transcript === 4));
    await handoff.locator('#bubble.live #messages').getByText('Proceed?', { exact: true }).waitFor();
    await handoff.waitForFunction(() => !!window.__handoffMotion?.shell && !!window.__handoffMotion?.text);
    assert.deepEqual(await handoff.evaluate(() => window.__handoffMotion), { shell: 100, text: 'fade-in' });
    assert.deepEqual(await calls(handoff, 'show_chat'), [{ chat: 4, notice: true, showing: 40, have: [] }]);
    await approval.emulateMedia({ reducedMotion: 'no-preference' });
    await approval.evaluate(() => window.__emit('approval-inline', 1));
    assert.deepEqual(await calls(approval, 'approval_hide'), [{ id: 1 }]);
    assert.deepEqual(await approval.evaluate(() => {
      window.__emit('approval-inline', 2); // host reports the matching requester inline
      return window.__calls.filter(([cmd]) => cmd === 'approval_hide').map(([, args]) => args);
    }), [{ id: 1 }, { id: 2 }]); // hide issued immediately, no exit animation wait
    await approval.waitForFunction(() => window.__hidden === 2);
    await handoff.evaluate(() => window.__releasePicker());
    await approval.evaluate(() => window.__emit('approval-reopen', {
      ...window.__firstReview, id: 3,
    }));
    await approval.locator('#bubble.live #approve-body').getByText('Proceed?', { exact: true }).waitFor();
    assert.deepEqual(await approval.evaluate(() => {
      window.__emit('approval-pointer-left', 3);
      const motion = document.querySelector('#bubble').getAnimations().find(a => a.animationName === 'morph-out');
      return [motion?.effect.getTiming().duration, window.__hidden];
    }), [360, 2]); // normal tuck (plus its CSS delay), rather than hiding immediately
    await approval.waitForFunction(() => window.__hidden === 3);
    assert.ok(!(await approval.evaluate(() => window.__closed)));
    await approval.emulateMedia({ reducedMotion: 'reduce' });
    await approval.evaluate(() => window.__emit('approval-reopen', { ...window.__firstReview, id: 4 }));
    await approval.locator('#bubble.live #approve-body').getByText('Proceed?', { exact: true }).waitFor();
    // Reduced motion: no tuck. It parks (transparent at once, so a later show can't flash
    // the old review), then hides once that frame is drawn.
    assert.deepEqual(await approval.evaluate(() => {
      window.__emit('approval-pointer-left', 4);
      const b = document.querySelector('#bubble');
      return [b.classList.contains('live'), getComputedStyle(b).opacity, b.getAnimations().length];
    }), [false, '0', 0]);
    await approval.waitForFunction(() => window.__hidden === 4, null, { timeout: 1000 });
    console.log('PASS pointer exit plays the tuck unless reduced motion is enabled');
    await main(3);
    console.log('PASS handoff shows the inline request with short motion before picker refresh and immediately hides only the matching review');

    // The regular Chat control also takes the fast path, with no change of selection.
    await handoff.goto(url + '?handoff&current');
    await handoff.waitForFunction(() => window.__emitted?.some(([event]) => event === 'bubble-ready')
      && window.__calls?.some(([cmd]) => cmd === 'list_conversations'));
    await handoff.evaluate(() => {
      window.__chatMotion = new Promise(resolve => document.querySelector('#bubble').addEventListener('animationstart', function enter(event) {
        if (event.animationName !== 'bubble-in') return;
        this.removeEventListener('animationstart', enter);
        resolve(this.getAnimations().find(a => a.animationName === 'bubble-in').effect.getTiming().duration);
      }));
      window.__emit('approval-active', true);
      window.__emit('bubble-show', { mode: 'chat', showing: 41 });
    });
    await handoff.locator('#bubble.live #messages').getByText('Proceed?', { exact: true }).waitFor();
    assert.equal(await handoff.evaluate(() => window.__chatMotion), 100);
    assert.deepEqual(await calls(handoff, 'show_chat'), []);
    console.log('PASS opening regular Chat during review is fast and keeps the current selection');

    // Closing reports its animation in progress before the final tuck IPC, so the native
    // pill can wait until it has detached from the closed chat's side.
    await chat.evaluate(() => window.__emit('bubble-close'));
    await chat.waitForFunction(() => window.__calls.some(([cmd]) => cmd === 'tuck_away'));
    const order = await chat.evaluate(() => window.__calls.map(([cmd, args]) => cmd === 'mark_read' && args.tucking ? 'start' : cmd));
    assert.ok(order.indexOf('start') >= 0 && order.indexOf('start') < order.indexOf('tuck_away'));
    console.log('PASS the chat reports tucking before the native window hides');
    console.log('ALL PASS');
  } finally { await browser.close(); }
})().catch(e => { console.error(e); process.exitCode = 1; });
