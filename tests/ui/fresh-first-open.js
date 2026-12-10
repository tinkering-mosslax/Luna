// A new Luna profile can still have provider history and agents to discover.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const file = path.join(ui, '__fresh-first-open.html');
const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
const setup = `window.__LUNA_PREWARM = !location.search.includes('cold');
  window.__MOCK = { handle(cmd, args) {
    if (cmd === 'get_snapshot') return { chat: 1, selection: { project: '', worktree: '', agent: 'pi', conversation: '' }, items: [], chats: [] };
    if (cmd === 'get_agents') return new Promise(resolve => {
      window.__finishAgents = () => resolve([
        { id: 'pi', name: 'Pi', available: false }, { id: 'claude', name: 'Claude Code', available: true },
      ]);
    });
    if (cmd === 'get_projects') return new Promise(resolve => {
      window.__finishProjects = () => resolve({ projects: [{ name: 'Notes', path: 'C:/Notes' }] });
    });
    if (cmd === 'take_dropped') return ['C:/Notes/fresh.txt'];
    if (cmd === 'select') return { chat: 2, selection: args.selection, items: [], chats: [] };
    if (cmd === 'get_worktrees') return new Promise(resolve => {
      window.__finishTrees = () => resolve([{ name: 'Notes', path: args.path, isMain: true }]);
    });
  }};`;

(async () => {
  const browser = await chromium.launch();
  try {
    fs.writeFileSync(file, fs.readFileSync(path.join(ui, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>',
      `<script>${setup}${mock}</script><script src="chat.js"></script>`));
    for (const cold of [false, true]) {
      const p = await browser.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'reduce' });
      try {
        const errors = [];
        p.on('pageerror', e => errors.push(e.message));
        await p.goto(`${pathToFileURL(file).href}${cold ? '?cold' : ''}`);
        await p.waitForFunction(() => window.__finishProjects && window.__finishAgents);
        if (!cold) {
          await p.waitForFunction(() => window.__emitted?.some(([e]) => e === 'bubble-ready'));
          assert.equal(await p.locator('#bubble.live').count(), 0, 'no unsolicited reveal');
          await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat', showing: 1 }));
        }
        const loading = p.locator('#context.open #chat-discovery');
        await p.locator('#bubble.live #context.open').waitFor({ state: 'visible', timeout: 2000 });
        await loading.waitFor({ state: 'visible' });
        assert.equal(await p.locator('#picker').isVisible(), false);
        assert.equal(await p.locator('#input').isDisabled(), true);
        await p.evaluate(() => window.__emit('dropped'));
        assert.equal(await p.evaluate(() => window.__calls.some(([c]) => ['select', 'mark_read', 'take_dropped'].includes(c))), false);
        await p.evaluate(() => { window.__finishProjects(); window.__finishAgents(); });
        await p.waitForFunction(() => window.__finishTrees);
        assert.equal(await loading.isVisible(), true, 'selection is not actionable during the worktree lookup');
        await p.evaluate(() => window.__finishTrees());
        await loading.waitFor({ state: 'hidden' });
        assert.equal(await p.locator('#picker').isVisible(), true);
        assert.equal(await p.locator('#sel-project').inputValue(), 'C:/Notes');
        assert.equal(await p.locator('#sel-worktree').inputValue(), 'C:/Notes');
        assert.equal(await p.locator('#sel-agent [aria-checked="true"]').textContent(), 'Claude Code');
        assert.equal(await p.locator('#input').isEnabled(), true);
        await p.locator('#btn-picker-close').click();
        await p.locator('#attachments').getByText('fresh.txt', { exact: true }).waitFor({ state: 'visible' });
        assert.deepEqual(errors, []);
      } finally { await p.close(); }
    }
    console.log('ALL PASS');
  } finally {
    await browser.close();
    fs.rmSync(file, { force: true });
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
