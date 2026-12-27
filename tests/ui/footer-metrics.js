// The footer's model and context show the moment a chat does: what that agent and that
// conversation last reported, until the agent reports again. Opening Chat starts no agent;
// beginning to type does, once.
const assert = require('node:assert/strict');
const fs = require('fs');
const path = require('path');
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const page = UI + '/__footer-metrics.html';
  const handle = `(c, a) => {
    if (c === 'get_snapshot') return { chat: 1, selection: { project: 'F:/Tinkering/Mosslax', worktree: 'F:/Tinkering/Mosslax', agent: 'pi', conversation: 'c1' }, items: [], model: window.__live ? 'Opus' : '', context: window.__live ? { used: 30000, limit: 200000 } : null };
    if (c === 'select') return { chat: 2, selection: a.selection, items: [], model: '', context: null };
  }`;
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>',
    `<script>window.__live=!localStorage.getItem('luna.chatMetrics');window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  try {
    const ctx = await b.newContext({ viewport: { width: 680, height: 900 } });
    const p = await ctx.newPage();
    const errors = [];
    p.on('pageerror', (e) => errors.push(e.message));
    await p.goto('file://' + page);
    await p.locator('#chat-model', { hasText: 'Model: Opus' }).waitFor();
    await p.locator('#chat-context', { hasText: 'Context: 15%' }).waitFor();
    assert.equal(await p.locator('#chat-model').evaluate((e) => e.classList.contains('stale')), false, 'live: full brightness');
    // Luna restarts: the chat has no reading yet, but last time's shows at once
    await p.reload();
    await p.locator('#chat-model', { hasText: 'Model: Opus' }).waitFor({ timeout: 3000 });
    await p.locator('#chat-context', { hasText: 'Context: 15%' }).waitFor({ timeout: 3000 });
    assert(await p.locator('#chat-model').evaluate((e) => e.classList.contains('stale')), 'last known');
    const warms = () => p.evaluate(() => window.__calls.filter(([c]) => c === 'warm_agent').map(c => c[1]));
    await p.evaluate(() => window.__emit('bubble-close', {}));
    await p.waitForTimeout(700);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat', showing: 9 }));
    await p.waitForFunction(() => document.activeElement?.id === 'input');
    assert.deepEqual(await warms(), [], 'looking at Chat starts nothing');
    await p.locator('#input').pressSequentially('Hello');
    assert.deepEqual(await warms(), [{ chat: 1 }], 'the first letter gets Pi ready, once');
    await p.locator('#input').fill('');
    // the agent reports: live, full brightness
    await p.evaluate(() => window.__emit('chat', { kind: 'status', chat: 1, selection: { agent: 'pi', conversation: 'c1' }, model: 'Sonnet', context: { used: 50000, limit: 200000 } }));
    await p.locator('#chat-model', { hasText: 'Model: Sonnet' }).waitFor();
    assert.equal(await p.locator('#chat-model').evaluate((e) => e.classList.contains('stale')), false);
    // The status belongs to the current chat and never pulls focus from a draft.
    await p.locator('#input').focus();
    const state = (payload) => p.evaluate((data) => window.__emit('chat', { kind: 'status', chat: 1, ...data }), payload);
    await state({ busy: true, compacting: true, chat: 2 });
    assert.equal(await p.locator('#status').textContent(), '', 'background chat is not shown here');
    await p.emulateMedia({ reducedMotion: 'reduce' });
    await state({ busy: true, compacting: true });
    const status = p.getByRole('status').filter({ hasText: /^Compacting$/ });
    await status.waitFor();
    await p.locator('.chat-head').screenshot({ path: path.join(__dirname, 'out', 'chat-compacting.png') });
    assert.equal(await status.getAttribute('role'), 'status');
    assert.equal(await status.evaluate((e) => getComputedStyle(e, '::before').animationName), 'none');
    assert.equal(await p.evaluate(() => document.activeElement.id), 'input');
    assert.equal(await p.locator('.typing').count(), 0, 'no duplicate typing animation');
    await state({ busy: true, compacting: true, waitingForYou: true });
    await p.locator('#status', { hasText: 'Waiting for you' }).waitFor();
    await state({ busy: true, compacting: false });
    await p.locator('#status', { hasText: 'Working' }).waitFor();
    await state({ busy: false });
    await p.locator('#status').waitFor({ state: 'hidden' });
    await state({ busy: true, compacting: true });
    await status.waitFor();

    // another conversation: no compaction state or context inherited from the first one.
    await p.click('#btn-new');
    await p.locator('#chat-context', { hasText: 'Context: 0%' }).waitFor();
    assert.equal(await p.locator('#chat-model').textContent(), 'Model: Sonnet');
    await p.locator('#status').waitFor({ state: 'hidden' });
    assert.deepEqual(errors, []);
    console.log('PASS live/cached metrics and per-chat compaction status, focus, and reduced motion');
    console.log('ALL PASS');
  } finally {
    fs.rmSync(page, { force: true });
    await b.close();
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
